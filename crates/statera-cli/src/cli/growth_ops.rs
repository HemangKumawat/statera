//! CLI handlers for `crm`, `doc`, `bank`, and `hospitality`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;
use statera_core::banking::{render_epc_girocode_payload, render_qr_svg};
use statera_core::growth::{Channel, ConsentBasis, SendPurpose, hospitality_snapshot_preset};
use statera_core::hospitality::DiningMode;
use statera_store::db::StateraDb;
use statera_store::slice6::{NewOpportunity, WorkflowStepInput};
use statera_store::slice8::{DocIngestRequest, NewMenuItem, extract_text_from_bytes};

use crate::cli::args::{BankAction, CrmAction, DocAction, HospitalityAction};
use crate::s8_web;

pub fn handle_crm(db_path: &Path, action: CrmAction) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        CrmAction::ContactAdd {
            name,
            email,
            phone,
            utm,
            consent_whatsapp,
        } => {
            let row = db.upsert_crm_contact(1, &name, &email, &phone, &utm, None)?;
            if consent_whatsapp {
                db.record_crm_consent(
                    row.id,
                    Channel::Whatsapp,
                    ConsentBasis::Consent,
                    true,
                    "cli-opt-in",
                )?;
            }
            println!("{}", serde_json::to_string_pretty(&row)?);
        }
        CrmAction::OppAdd {
            contact_id,
            pipeline,
            stage,
            title,
            value_minor,
        } => {
            let row = db.create_crm_opportunity(&NewOpportunity {
                company_id: 1,
                contact_id,
                pipeline_name: &pipeline,
                stage_name: &stage,
                title: &title,
                monetary_value_minor: value_minor,
                vendor_id: None,
            })?;
            println!("{}", serde_json::to_string_pretty(&row)?);
        }
        CrmAction::OppConvert {
            id,
            product_id,
            qty,
        } => {
            let ord = db.convert_opportunity_to_order(id, product_id, qty, 1900)?;
            println!("{}", serde_json::to_string_pretty(&ord)?);
        }
        CrmAction::WorkflowAdd {
            name,
            trigger,
            max_visits,
        } => {
            let row = db.create_crm_workflow(1, &name, &trigger, false, true, max_visits)?;
            println!("{}", serde_json::to_string_pretty(&row)?);
        }
        CrmAction::WorkflowRun {
            workflow_id,
            contact_id,
            effect_key,
            channel,
            quiet_window,
            carrier_cost_minor,
        } => {
            let ch = match channel.to_ascii_lowercase().as_str() {
                "email" => Channel::Email,
                "sms" => Channel::Sms,
                _ => Channel::Whatsapp,
            };
            let res = db.run_crm_workflow_step(&WorkflowStepInput {
                workflow_id,
                contact_id,
                effect_key: &effect_key,
                channel: ch,
                purpose: SendPurpose::Promo,
                in_quiet_window: quiet_window,
                carrier_cost_minor,
            })?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        CrmAction::SnapshotHospitality => {
            let spec = hospitality_snapshot_preset();
            let res = db.apply_vertical_snapshot(1, &spec, 0, true)?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        CrmAction::ReviewRequest {
            contact_id,
            source_doc,
        } => {
            let res = db.request_review_for_source(contact_id, Channel::Whatsapp, &source_doc)?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
    }
    Ok(())
}

pub fn handle_doc(db_path: &Path, action: DocAction) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        DocAction::Ingest {
            file,
            company,
            vault_dir,
            ollama_url,
            ollama_model,
        } => {
            let orig = file
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("document.txt")
                .to_owned();
            let raw_bytes = fs::read(&file)?;
            let extracted = extract_text_from_bytes(&orig, &raw_bytes);
            let venues: Vec<String> = db
                .list_venue_spaces(company)
                .unwrap_or_default()
                .into_iter()
                .map(|v| v.venue_name)
                .collect();
            let (hint, source) = match ollama_url.as_deref() {
                Some(url) if !url.trim().is_empty() => {
                    match s8_web::query_ollama_doc_hint(
                        url,
                        &ollama_model,
                        &orig,
                        &extracted,
                        &venues,
                    ) {
                        Some(h) => (Some(h), format!("ollama_gpu:{ollama_model}")),
                        None => (None, "builtin_fallback".to_owned()),
                    }
                }
                _ => (None, "builtin".to_owned()),
            };
            let res = db.ingest_and_autosort_document(
                company,
                vault_dir.as_deref(),
                &DocIngestRequest {
                    original_filename: orig,
                    raw_bytes,
                    text_override: Some(extracted),
                    hint,
                    classifier_source: source,
                },
            )?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        DocAction::ScanDir {
            inbox_dir,
            company,
            vault_dir,
            ollama_url,
            ollama_model,
        } => {
            let venues: Vec<String> = db
                .list_venue_spaces(company)
                .unwrap_or_default()
                .into_iter()
                .map(|v| v.venue_name)
                .collect();
            let mut paths: Vec<PathBuf> = Vec::new();
            for entry in fs::read_dir(&inbox_dir)? {
                let p = entry?.path();
                if p.is_file() {
                    paths.push(p);
                }
            }
            paths.sort();
            let mut results = Vec::new();
            for p in paths {
                let orig = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("doc.txt")
                    .to_owned();
                let raw_bytes = fs::read(&p)?;
                let extracted = extract_text_from_bytes(&orig, &raw_bytes);
                let (hint, source) = match ollama_url.as_deref() {
                    Some(url) if !url.trim().is_empty() => {
                        match s8_web::query_ollama_doc_hint(
                            url,
                            &ollama_model,
                            &orig,
                            &extracted,
                            &venues,
                        ) {
                            Some(h) => (Some(h), format!("ollama_gpu:{ollama_model}")),
                            None => (None, "builtin_fallback".to_owned()),
                        }
                    }
                    _ => (None, "builtin".to_owned()),
                };
                let res = db.ingest_and_autosort_document(
                    company,
                    Some(&vault_dir),
                    &DocIngestRequest {
                        original_filename: orig,
                        raw_bytes,
                        text_override: Some(extracted),
                        hint,
                        classifier_source: source,
                    },
                )?;
                results.push(res);
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({ "company_id": company, "scanned": results.len(), "results": results }))?
            );
        }
        DocAction::Search { query, company } => {
            println!("{}", serde_json::to_string_pretty(&db.search_doc_vault(company, &query)?)?);
        }
        DocAction::List { company } => {
            println!("{}", serde_json::to_string_pretty(&db.list_doc_vault(company)?)?);
        }
    }
    Ok(())
}

pub fn handle_bank(db_path: &Path, action: BankAction) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        BankAction::ImportCamt {
            file,
            account,
            period,
        } => {
            let mut db = StateraDb::open(db_path)?;
            let xml = fs::read_to_string(&file)?;
            let rep = db.import_camt053_bank_statement(1, period, &account, &xml)?;
            println!("{}", serde_json::to_string_pretty(&rep)?);
        }
        BankAction::Girocode {
            bic,
            name,
            iban,
            amount_minor,
            remittance,
            svg_out,
        } => {
            let payload =
                render_epc_girocode_payload(&bic, &name, &iban, amount_minor, &remittance)
                    .ok_or("invalid GiroCode parameters (IBAN >= 15, name non-empty, amount > 0)")?;
            let svg = render_qr_svg(&payload, 240).ok_or("QR code encoding failed")?;
            if let Some(p) = svg_out {
                fs::write(&p, &svg)?;
            }
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &json!({ "ok": true, "payload": payload, "svg_bytes": svg.len() })
                )?
            );
        }
    }
    Ok(())
}

pub fn handle_hospitality(
    db_path: &Path,
    action: HospitalityAction,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        HospitalityAction::AddVenue {
            venue,
            room,
            seated,
            standing,
            notes,
        } => {
            let r = db.add_venue_space(1, &venue, &room, seated, standing, &notes)?;
            println!("{}", serde_json::to_string_pretty(&r)?);
        }
        HospitalityAction::AddMenu {
            venue,
            category,
            name,
            price_minor,
            dining_mode,
            allergens,
        } => {
            let r = db.add_menu_item(
                1,
                &NewMenuItem {
                    venue_name: venue,
                    category,
                    name,
                    price_minor,
                    dining_mode: DiningMode::parse(&dining_mode),
                    allergens,
                },
            )?;
            println!("{}", serde_json::to_string_pretty(&r)?);
        }
        HospitalityAction::VoucherIssue {
            code,
            recipient,
            amount_minor,
            period,
        } => {
            if db.is_latched_de_prod()? || statera_store::slice9::FiscalMode::from_env() == statera_store::slice9::FiscalMode::DeProd {
                return Err("German KassenSichV de_prod forbids unsigned CLI cash voucher issuance; use /api/v2/pos/vouchers or /api/v3/gutschein/orders".into());
            }
            let r = db.issue_gift_voucher(1, period, &code, &recipient, amount_minor)?;
            println!("{}", serde_json::to_string_pretty(&r)?);
        }
        HospitalityAction::VoucherRedeem {
            code,
            amount_minor,
            venue,
            period,
        } => {
            if db.is_latched_de_prod()? || statera_store::slice9::FiscalMode::from_env() == statera_store::slice9::FiscalMode::DeProd {
                return Err("Database is in German de_prod mode: POS voucher redemptions require live certified BSI TSE signing via /api/v3/gutschein/redeem-split".into());
            }
            let r = db.redeem_gift_voucher(1, period, &code, amount_minor, &venue)?;
            println!("{}", serde_json::to_string_pretty(&r)?);
        }
    }
    Ok(())
}
